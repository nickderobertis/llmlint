//! `examples`: every verdict a suite's cases expect of a rule, as an example
//! any product can show the rule by. Each is read from the case and its commit
//! alone, so it shows what the test holds llmlint to; no model is asked.

use std::collections::BTreeSet;

use onevcs::history::Commit;
use onevcs::{LinkAnswer, LinkRequest};
use serde::Serialize;

use crate::cases::{self, Ask, Case};
use crate::documents::{Example, FilePath, RepositoryId, RuleExamples, SchemaVersion, Url};
use crate::error::{Error, Program, Result};
use crate::llmlint::{Declared, Llmlint};
use crate::locate;
use crate::names::{CaseName, CommitId, RuleName};
use crate::repo::{self, Repo};
use crate::report::quoted;
use crate::suite::{self, Context};
use crate::validate::{self, Asker, PullRequests};

/// What `examples` answers: the `rule-examples` document, which is all of it
/// that is serialized, and the cases missing from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Examples {
    /// The examples, in the order the suite gives their expectations.
    #[serde(flatten)]
    pub document: RuleExamples,
    /// The cases no example could be made of.
    #[serde(skip)]
    pub left_out: Vec<LeftOut>,
}

/// A case left out of the examples, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    /// The case.
    pub case: CaseName,
    /// Why no example could be made of it.
    pub reason: String,
}

impl std::fmt::Display for LeftOut {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "left out case {:?}: {}", self.case, self.reason)
    }
}

impl Examples {
    /// The exit code: 1 when a case was left out, else 0.
    pub fn exit_code(&self) -> u8 {
        u8::from(!self.left_out.is_empty())
    }

    /// The examples as text for a terminal.
    pub fn to_human(&self) -> String {
        let mut out = String::new();
        for example in &self.document.examples {
            out.push_str(&format!(
                "{} {}: {}\n",
                example.verdict.as_str(),
                example.rule,
                example.case
            ));
            if let Some(id) = &example.rule_id {
                out.push_str(&format!("  rule {}\n", id.as_str()));
            }
            let page = match &example.url {
                Some(url) => url.as_str(),
                None => &example.commit,
            };
            let subject = example.subject.as_deref().unwrap_or("no subject");
            out.push_str(&format!("  commit {subject} ({page})\n"));
            for place in &example.at {
                out.push_str(&format!("  at {place}\n{}", quoted(&place.text)));
            }
            for rationale in &example.rationales {
                out.push_str(&format!("  rationale: {rationale}\n"));
            }
            out.push('\n');
            for line in example.patch.lines() {
                out.push_str(&format!("    {line}\n"));
            }
            out.push('\n');
        }
        out.push_str(&format!("{} example(s)\n", self.document.examples.len()));
        out
    }
}

/// The verdicts `case` expects of the rules in `wanted` (every rule when it is
/// empty), in its own order.
fn verdicts<'a>(
    case: &'a Case,
    wanted: &'a BTreeSet<&RuleName>,
) -> impl Iterator<Item = (&'a RuleName, cases::Verdict)> {
    case.expect.iter().filter_map(|e| match e.ask {
        Ask::Result(verdict) if wanted.is_empty() || wanted.contains(&e.rule) => {
            Some((&e.rule, verdict))
        }
        _ => None,
    })
}

/// Make the examples of the cases `filters` select, of the rules in `rules`
/// alone when it names any.
pub fn examples(ctx: &Context, filters: &[String], rules: &[RuleName]) -> Result<Examples> {
    let repo = Repo::open(&ctx.cwd)?;
    let mut selected = suite::select(
        cases::discover(&ctx.cases_root, &ctx.settings.cases)?,
        filters,
    )?;
    let bin = locate::locate(Program::Llmlint, ctx.settings.llmlint.bin.as_ref())?;
    let declared = Llmlint::probe(&bin.program, None, &repo.root)?.declared(&repo.root)?;
    let expected: BTreeSet<&RuleName> = selected
        .iter()
        .flat_map(|loaded| loaded.case.expect.iter().map(|e| &e.rule))
        .collect();
    if let Some(unknown) = rules
        .iter()
        .find(|rule| !declared.ids.contains_key(*rule) && !expected.contains(rule))
    {
        return Err(Error::Usage(format!(
            "rule filter {unknown:?} names a rule no config llmlint loads today declares and no \
             selected case expects anything of; fix the rule's name"
        )));
    }
    let wanted: BTreeSet<&RuleName> = rules.iter().collect();
    // A case with nothing to show has no history to fetch either.
    selected.retain(|loaded| verdicts(&loaded.case, &wanted).next().is_some());
    let pull_requests = PullRequests::gather(
        &repo,
        selected
            .iter()
            .filter_map(|l| Some((l.case.pull_request?, &*l.case.commit))),
    )?;
    let made = suite::in_parallel(ctx.settings.max_parallel.get(), &selected, |loaded| {
        of_case(&repo, &pull_requests, &declared, &loaded.case, &wanted)
    });
    let mut answer = Examples {
        document: RuleExamples {
            schema_version: SchemaVersion,
            examples: Vec::new(),
        },
        left_out: Vec::new(),
    };
    for (loaded, made) in selected.iter().zip(made) {
        match made {
            Ok(examples) => answer.document.examples.extend(examples),
            Err(error) => {
                let name = &loaded.case.name;
                let reason = error.to_string();
                let named = format!("{}: ", Asker::Case(name));
                answer.left_out.push(LeftOut {
                    case: name.clone(),
                    reason: reason.strip_prefix(&named).unwrap_or(&reason).to_string(),
                });
            }
        }
    }
    Ok(answer)
}

/// The examples one case gives.
fn of_case(
    repo: &Repo,
    pull_requests: &PullRequests,
    declared: &Declared,
    case: &Case,
    wanted: &BTreeSet<&RuleName>,
) -> Result<Vec<Example>> {
    let commit = validate::check_case(repo, pull_requests, case)?.map_err(Error::Refused)?;
    let patch = repo.commit_patch(&commit)?;
    let unreadable = |reason: String| Error::Repository {
        repo: repo.root.clone(),
        reason,
    };
    let base = commit
        .parents
        .first()
        .map(|parent| CommitId::try_from(parent.0.as_str()))
        .transpose()
        .map_err(unreadable)?;
    let files = files(repo, &commit)?;
    let url = declared
        .repository
        .as_ref()
        .and_then(|repository| commit_page(repository, &commit));
    verdicts(case, wanted)
        .map(|(rule, verdict)| {
            let mut at = Vec::new();
            let mut rationales = Vec::new();
            for expectation in case.expect.iter().filter(|e| e.rule == *rule) {
                match &expectation.ask {
                    Ask::At(place) => at.push(
                        patch
                            .find(place)
                            .map_err(|why| {
                                Error::Refused(validate::place_not_in_change(
                                    &case.name, rule, place, &why,
                                ))
                            })?
                            .place,
                    ),
                    Ask::Rationale(text) => rationales.push(text.clone()),
                    Ask::Result(_) | Ask::Relevant(_) => {}
                }
            }
            Ok(Example {
                rule_id: declared.ids.get(rule).cloned(),
                rule: rule.clone(),
                verdict,
                case: case.name.clone(),
                subject: Some(commit.summary.clone()).filter(|s| !s.trim().is_empty()),
                repository: declared.repository.clone(),
                commit: case.commit.clone(),
                base: base.clone(),
                pull_request: case.pull_request,
                url: url.clone(),
                files: files.clone(),
                patch: patch.text.clone(),
                at,
                rationales,
            })
        })
        .collect()
}

/// The paths a commit changed, both of a rename's.
fn files(repo: &Repo, commit: &Commit) -> Result<Vec<FilePath>> {
    repo.commit_changes(commit)?
        .iter()
        .flat_map(repo::paths)
        .map(|path| {
            // As the patch gives a name: a byte that is not UTF-8 as `�`.
            FilePath::try_from(path.to_string_lossy().into_owned()).map_err(|reason| {
                Error::Repository {
                    repo: repo.root.clone(),
                    reason,
                }
            })
        })
        .collect()
}

/// Where a person reads `commit`; `None` on a host with no known pages.
fn commit_page(repository: &RepositoryId, commit: &Commit) -> Option<Url> {
    let request = LinkRequest::Commit {
        repository: repository.as_str().to_string(),
        commit: commit.id.0.clone(),
    };
    match onevcs::web_link(&request) {
        LinkAnswer::Linked { url } => Url::try_from(url).ok(),
        LinkAnswer::Unlinked { .. } => None,
    }
}

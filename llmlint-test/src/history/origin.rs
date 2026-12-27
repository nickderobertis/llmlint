//! The seam every question reads through, which knows nothing of files.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::query::SessionId;
use crate::documents::{
    CaseResult, CaseStatus, Digest, Directory, DiscoveredBy, Discovery, LintPart, LintUnavailable,
    Outcome, RepositoryId, RuleEvaluation, RuleId, RuleRef, SuiteId, SuiteRow, TestEvaluation,
    TestSuite, ToolVersion, Url, Wording,
};
use crate::error::Result;
use crate::names::{CaseName, CommitId, PullRequest, RuleName};

/// One suite run whole.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Recorded {
    pub suite: TestSuite,
    /// Every rule judged in it, which the lists below name by their place here.
    pub rules: Vec<RuleRef>,
    pub evaluations: Vec<(usize, TestEvaluation)>,
    /// The text behind every `definition_digest` of `evaluations`.
    pub wordings: Vec<(usize, Digest, String)>,
}

impl Recorded {
    /// From the shapes a suite run is handed over in.
    pub fn of(suite: &TestSuite, evaluations: &[RuleEvaluation], wordings: &[Wording]) -> Recorded {
        let mut rules: Vec<RuleRef> = Vec::new();
        let mut number =
            |rule: &RuleRef| place_of(&mut rules, |known| known == rule, || rule.clone());
        let evaluations = evaluations
            .iter()
            .map(|e| (number(&e.rule), e.evaluation.clone()))
            .collect();
        let wordings = wordings
            .iter()
            .map(|w| (number(&w.rule), w.digest.clone(), w.description.clone()))
            .collect();
        Recorded {
            suite: suite.clone(),
            rules,
            evaluations,
            wordings,
        }
    }
}

/// One suite run as a list needs it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct Summary {
    pub row: SuiteRow,
    /// Every rule expected of or judged, which its cases name by their place here.
    pub rules: Vec<(Option<RuleId>, RuleName)>,
    pub wordings: Vec<Digest>,
    pub cases: Vec<CaseSummary>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct CaseSummary {
    pub name: CaseName,
    pub subject: Option<String>,
    pub commit: CommitId,
    pub base: Option<CommitId>,
    pub pull_request: Option<PullRequest>,
    pub url: Option<Url>,
    pub status: CaseStatus,
    pub passed: CaseResult,
    /// The rules it expects something of, each once, in its order.
    pub expects: Vec<usize>,
    /// Each rule judged, its outcome, and the wording judged.
    pub judged: Vec<(usize, Outcome, Option<usize>)>,
    /// The sessions its lint run was judged in, and their records.
    pub sessions: Vec<SessionId>,
}

impl Recorded {
    /// Whether it counts its cases as they are, each named once and judged once by a
    /// rule, and every suite run, case, rule and wording its lists name is there.
    fn is_whole(&self) -> bool {
        let (row, cases) = (&self.suite.row, &self.suite.cases);
        let names: BTreeSet<&CaseName> = cases.iter().map(|case| &case.name).collect();
        let judged: BTreeSet<_> = self
            .evaluations
            .iter()
            .filter_map(|(rule, evaluation)| {
                let rule = self.rules.get(*rule)?;
                Some((&evaluation.case, &rule.id, &rule.name))
            })
            .collect();
        let worded = |at: usize, wanted: &Digest| {
            let mut wordings = self.wordings.iter();
            wordings.any(|(rule, digest, _)| *rule == at && digest == wanted)
        };
        counts_agree(row, cases.iter().map(|case| (&case.name, case.passed)))
            && judged.len() == self.evaluations.len()
            && self
                .wordings
                .iter()
                .all(|(rule, ..)| *rule < self.rules.len())
            && self.evaluations.iter().all(|(rule, evaluation)| {
                let digest = evaluation.definition_digest.as_ref();
                evaluation.suite == row.id
                    && names.contains(&evaluation.case)
                    && digest.is_none_or(|digest| worded(*rule, digest))
            })
    }

    /// This, where it is suite run `id` and nothing in it leads nowhere.
    pub fn held_to(self, id: &SuiteId) -> Option<Recorded> {
        (self.suite.row.id == *id && self.is_whole()).then_some(self)
    }
}

impl Summary {
    /// Whether it is suite run `id`, and every case it counts and every rule and
    /// wording they name is there.
    pub fn is_of(&self, id: &SuiteId) -> bool {
        let rules = |rule: &usize| *rule < self.rules.len();
        self.row.id == *id
            && counts_agree(&self.row, self.cases.iter().map(|c| (&c.name, c.passed)))
            && self.cases.iter().all(|case| {
                case.expects.iter().all(rules)
                    && case.judged.iter().all(|(rule, _, wording)| {
                        rules(rule) && wording.is_none_or(|at| at < self.wordings.len())
                    })
            })
    }

    /// `sessions` holds those of each case that has any.
    pub fn of(recorded: &Recorded, sessions: &BTreeMap<CaseName, Vec<SessionId>>) -> Summary {
        let mut rules: Vec<(Option<RuleId>, RuleName)> = Vec::new();
        let mut wordings: Vec<Digest> = Vec::new();
        let mut number = |rule: &RuleRef| {
            place_of(
                &mut rules,
                |(id, name)| *id == rule.id && *name == rule.name,
                || (rule.id.clone(), rule.name.clone()),
            )
        };
        let mut cases: Vec<CaseSummary> = Vec::with_capacity(recorded.suite.cases.len());
        for case in &recorded.suite.cases {
            let mut expects = Vec::new();
            for expectation in &case.expectations {
                let rule = number(&expectation.rule);
                if !expects.contains(&rule) {
                    expects.push(rule);
                }
            }
            cases.push(CaseSummary {
                name: case.name.clone(),
                subject: case.subject.clone(),
                commit: case.commit.clone(),
                base: case.base.clone(),
                pull_request: case.pull_request,
                url: case.url.clone(),
                status: case.status.clone(),
                passed: case.passed,
                expects,
                judged: Vec::new(),
                sessions: sessions.get(&case.name).cloned().unwrap_or_default(),
            });
        }
        for (rule, evaluation) in &recorded.evaluations {
            let Some(rule) = recorded.rules.get(*rule).map(&mut number) else {
                continue;
            };
            let wording = evaluation
                .definition_digest
                .as_ref()
                .map(|digest| place_of(&mut wordings, |known| known == digest, || digest.clone()));
            if let Some(case) = cases.iter_mut().find(|c| c.name == evaluation.case) {
                case.judged.push((rule, evaluation.outcome, wording));
            }
        }
        Summary {
            row: recorded.suite.row.clone(),
            rules,
            wordings,
            cases,
        }
    }
}

/// Whether `row` counts `cases` as they are, each of a name of its own.
fn counts_agree<'a>(
    row: &SuiteRow,
    cases: impl Iterator<Item = (&'a CaseName, CaseResult)> + Clone,
) -> bool {
    let names: BTreeSet<&CaseName> = cases.clone().map(|(name, _)| name).collect();
    let passed = cases.clone().filter(|(_, r)| *r == CaseResult::AsExpected);
    names.len() as u64 == row.case_count
        && cases.clone().count() == names.len()
        && passed.count() as u64 == row.passed_count
}

/// Where in `list` the item `is` finds stands, once `make` has added it if need be.
fn place_of<T>(list: &mut Vec<T>, is: impl Fn(&T) -> bool, make: impl FnOnce() -> T) -> usize {
    list.iter().position(is).unwrap_or_else(|| {
        list.push(make());
        list.len() - 1
    })
}

/// Whose suite runs belong together: a repository's, else those of a directory with
/// no hosted repository.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Home {
    Repository(RepositoryId),
    Directory(DiscoveredBy, Option<Directory>),
}

impl Home {
    pub fn of(row: &SuiteRow) -> Home {
        Home::at(
            row.repository.as_ref(),
            row.directory.as_ref(),
            &row.discovered_by,
        )
    }

    pub fn at(
        repository: Option<&RepositoryId>,
        directory: Option<&Directory>,
        discovered_by: &DiscoveredBy,
    ) -> Home {
        match repository {
            Some(repository) => Home::Repository(repository.clone()),
            None => Home::Directory(discovered_by.clone(), directory.cloned()),
        }
    }
}

/// A case's lint run, or the part of it asked for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum LintAnswer {
    /// llmlint's own document, with the facts of the real checkout.
    Document(Map<String, Value>),
    Unavailable(LintUnavailable, Option<ToolVersion>),
}

/// A history to ask.
pub(crate) trait Origin {
    /// Where each part of it stands.
    fn discovery(&self) -> Vec<Discovery>;

    /// Every suite run, newest first.
    fn summaries(&self) -> Result<Vec<Summary>>;

    /// One suite run whole.
    fn suite(&self, id: &SuiteId) -> Result<Option<Recorded>>;

    /// Part `what` of the lint run behind `case`, which has one; `index` says which
    /// conversation.
    fn lint(
        &self,
        suite: &SuiteId,
        case: &CaseName,
        what: LintPart,
        index: Option<u32>,
    ) -> Result<LintAnswer>;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Here and not in a journey: a file cut short is no summary at all, so nothing a
    /// user does leaves one that reads and disagrees with itself.
    #[test]
    fn a_summary_that_leads_nowhere_or_miscounts_is_no_suite_runs() {
        let suite: TestSuite = serde_json::from_str(include_str!(
            "../../tests/fixtures/history_documents/test-suite.json"
        ))
        .unwrap();
        let id = suite.row.id.clone();
        let whole = Summary::of(&Recorded::of(&suite, &[], &[]), &BTreeMap::new());
        assert!(whole.is_of(&id));
        let other = SuiteId::try_from("another".to_string()).unwrap();
        assert!(!whole.is_of(&other));
        let broken: [fn(&mut Summary); 6] = [
            |summary| summary.cases[0].expects = vec![99],
            |summary| summary.cases[0].judged = vec![(99, Outcome::Pass, None)],
            |summary| summary.cases[0].judged = vec![(0, Outcome::Pass, Some(99))],
            |summary| summary.row.passed_count = 0,
            |summary| summary.cases.truncate(1),
            |summary| summary.cases[1].name = summary.cases[0].name.clone(),
        ];
        for (n, how) in broken.iter().enumerate() {
            let mut summary = whole.clone();
            how(&mut summary);
            assert!(!summary.is_of(&id), "{n}");
        }
    }
}

//! Recording a suite run while it runs: each case's lint run kept by llmlint and
//! read back while its snapshot is there, and one record of it all at the end.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::SystemTime;

use super::lint_runs::{LintHistory, LintRun, SUITE_LABEL};
use super::origin::Recorded;
use super::query::{PruneSuites, RepositorySelector, SessionId};
use super::store::{CheckoutRule, LintRuns, Record, Running, Store};
use super::{clock, directory};
use crate::at::{At, Range};
use crate::cases::{Ask, Case};
use crate::documents::{
    CaseConversation, CaseRun, CaseStatus, Directory, DiscoveredBy, Expectation, ExpectationResult,
    Expected, FilePath, LabelKey, LabelValue, Place, Position, PruneMode, RepositoryId, RuleRef,
    RunId, SchemaVersion, Side, SuiteId, SuiteRow, TestEvaluation, TestSuite, ToolVersion,
};
use crate::error::{Error, Result};
use crate::links;
use crate::llmlint::{Kept, LintReport, Llmlint};
use crate::names::{CaseName, CommitId, RepoFile, RuleName};
use crate::report::{CaseReport, Cited, Ending, ExpectationReport, Outcome};
use crate::settings::{DiffRetention, Settings};

/// What a case's lint run left to record.
struct Linted {
    run: RunId,
    told: LintRun,
    /// Each expectation's places as llmlint named them, with the text there.
    cited: Vec<Vec<Place>>,
}

/// What a case is recorded from.
pub(crate) struct Ran<'a> {
    pub case: &'a Case,
    pub report: &'a CaseReport,
    /// The commit's subject line, once the commit was found.
    pub subject: Option<String>,
    /// The paths the commit changed, once it was found.
    pub files: Vec<FilePath>,
}

/// What came of recording a suite run.
#[derive(Debug, Default)]
pub(crate) struct Outcomes {
    /// Its id, when it was kept.
    pub id: Option<SuiteId>,
    /// What a person should know: why it was not kept, or what is left to remove.
    pub warnings: Vec<String>,
}

/// One suite run being recorded.
pub(crate) struct Recorder {
    store: Store,
    lint: LintHistory,
    running: Running,
    settings: Settings,
    llmlint_version: Option<ToolVersion>,
    repository: Option<RepositoryId>,
    checkout: Vec<CheckoutRule>,
    linted: Mutex<BTreeMap<CaseName, Linted>>,
    /// Whether an llmlint was started that may record a lint run.
    linting: AtomicBool,
    /// Why the record would not be whole.
    problems: Mutex<Vec<String>>,
}

impl Recorder {
    /// Begin recording the suite run `started` in the checkout at `root`.
    pub fn begin(
        settings: &Settings,
        cwd: &Path,
        root: &Path,
        llmlint: &Llmlint,
        started: SystemTime,
    ) -> Result<Recorder> {
        let store = Store::open(directory(settings, cwd)?)?;
        llmlint.check_history(root)?;
        let checkout = llmlint.checkout(root)?;
        let mut rules = checkout.rules;
        let mut names: BTreeSet<&RuleName> = BTreeSet::new();
        if let Some(twice) = rules.iter().find(|rule| !names.insert(&rule.name)) {
            return Err(Error::Llmlint {
                command: "rules --all".to_string(),
                cwd: root.to_path_buf(),
                reason: format!("it declares rule {:?} twice", twice.name),
            });
        }
        rules.iter_mut().for_each(link);
        let running = store.begin(
            started,
            checkout.repository.clone(),
            Directory::try_from(cwd.display().to_string()).ok(),
        )?;
        Ok(Recorder {
            lint: LintHistory::through(store.lint_directory(), settings.clone(), llmlint.clone()),
            store,
            running,
            settings: settings.clone(),
            llmlint_version: llmlint.release(),
            repository: checkout.repository,
            checkout: rules,
            linted: Mutex::default(),
            linting: AtomicBool::new(false),
            problems: Mutex::default(),
        })
    }

    /// How the `llmlint lint` about to start for a case is kept.
    pub fn begin_lint(&self) -> Kept {
        self.linting.store(true, Ordering::SeqCst);
        let directory = self.store.lint_directory();
        let diffs = match self.settings.history.diffs {
            DiffRetention::Kept => "--history-diffs",
            DiffRetention::NotKept => "--no-history-diffs",
        };
        let label = format!("{SUITE_LABEL}={}", self.running.facts.id.as_str());
        let args = [
            "--history",
            "--history-dir",
            &directory.display().to_string(),
            "--history-max-runs",
            "none",
            diffs,
            "--label",
            &label,
        ];
        Kept {
            args: args.map(String::from).to_vec(),
            stdin: self.running.stdin(),
        }
    }

    /// Take what `lint` left of `report`'s case, while the tree it judged is at
    /// `snapshot`.
    pub fn note(&self, snapshot: &Path, report: &CaseReport, lint: &LintReport) {
        let Some(run) = &lint.history_id else {
            return self.problem(format!(
                "llmlint kept no lint run of case {:?}: {}",
                &*report.name,
                lint.stderr.trim()
            ));
        };
        match self.lint.run(run) {
            Ok(told) => {
                let cited = report
                    .expectations
                    .iter()
                    .map(|e| self.places(snapshot, &e.cited))
                    .collect();
                let linted = Linted {
                    run: run.clone(),
                    told,
                    cited,
                };
                let mut all = self.linted.lock().expect("lock");
                all.insert(report.name.clone(), linted);
            }
            Err(error) => self.problem(error.to_string()),
        }
    }

    fn problem(&self, why: String) {
        self.problems.lock().expect("lock").push(why);
    }

    /// Text of the tested change, unless none of it is to be kept.
    fn kept_text(&self, text: String) -> String {
        match self.settings.history.diffs {
            DiffRetention::Kept => text,
            DiffRetention::NotKept => String::new(),
        }
    }

    /// Each of `cited` with the text that stands there in the judged tree, empty
    /// where nothing does. One that names no file a repository could hold stays
    /// among the violations alone.
    fn places(&self, snapshot: &Path, cited: &[Cited]) -> Vec<Place> {
        cited
            .iter()
            .filter_map(|cited| {
                let named = Path::new(cited.file.as_str());
                let inside = named.strip_prefix(snapshot).unwrap_or(named);
                let path = RepoFile::try_from(inside.to_str()?).ok()?;
                let text = lines_at(snapshot, &path, cited.range);
                Some(place(path, cited.range, Side::After, self.kept_text(text)))
            })
            .collect()
    }

    /// End a suite run that failed as a whole: it is not kept, and what its lint runs
    /// left goes with the next prune that covers it.
    pub fn abandon(self) {
        // One no llmlint was started for left nothing, and its file would only wait for
        // that prune too. Of any other, llmlint alone can say what it left.
        if !self.linting.load(Ordering::SeqCst) {
            let _ = self.store.forget(self.running);
        }
    }

    /// Keep the suite run of `cases`.
    pub fn finish(self, cases: &[Ran]) -> Outcomes {
        let mut outcomes = Outcomes::default();
        let problems = std::mem::take(&mut *self.problems.lock().expect("lock"));
        if !problems.is_empty() {
            outcomes.warnings.push(format!(
                "this suite run is not kept: {}",
                problems.join("; ")
            ));
            self.abandon();
            return outcomes;
        }
        let record = match self.record(cases) {
            Ok(record) => record,
            Err(error) => {
                outcomes
                    .warnings
                    .push(format!("this suite run is not kept: {error}"));
                return outcomes;
            }
        };
        let Recorder {
            store,
            lint,
            running,
            settings,
            ..
        } = self;
        let id = running.facts.id.clone();
        if let Err(error) = store.finish(running, &record) {
            outcomes
                .warnings
                .push(format!("this suite run is not kept: {error}"));
            return outcomes;
        }
        let row = &record.recorded.suite.row;
        let tidied = tidy(&store, &lint, &settings, row);
        if let Err(error) = tidied {
            outcomes.warnings.push(format!(
                "older suite runs are still to be removed, which the next prune or suite run \
                 does: {error}"
            ));
        }
        outcomes.id = Some(id);
        outcomes
    }

    fn record(&self, cases: &[Ran]) -> Result<Record> {
        let linted = std::mem::take(&mut *self.linted.lock().expect("lock"));
        let rules: Vec<RuleRef> = self.checkout.iter().map(rule_ref).collect();
        let mut recorded = Recorded {
            suite: self.suite(cases.len() as u64),
            rules: Vec::new(),
            evaluations: Vec::new(),
            wordings: Vec::new(),
        };
        let mut sessions = BTreeMap::new();
        let mut runs = BTreeSet::new();
        for ran in cases {
            let left = linted.get(&ran.case.name);
            let case = self.case_run(ran, left, &rules);
            recorded.suite.row.passed_count += u64::from(bool::from(case.passed));
            if let Some(left) = left {
                runs.insert(left.run.clone());
                let judged_in: Vec<SessionId> = left
                    .told
                    .conversations
                    .iter()
                    .flat_map(|c| c.session.iter().chain(&c.history_ids).cloned())
                    .collect();
                sessions.insert(ran.case.name.clone(), judged_in);
                self.evaluate(&mut recorded, ran, &case, &left.told, &rules);
            }
            recorded.suite.cases.push(case);
        }
        let recorded = recorded.held_to(&self.running.facts.id).ok_or_else(|| {
            Error::Usage("llmlint gave a rule more than one outcome in one lint run".to_string())
        })?;
        Ok(Record {
            recorded,
            checkout: self.checkout.clone(),
            sessions,
            lint_bytes: self.lint.remove(&runs, PruneMode::Counted)?.bytes,
        })
    }

    /// The suite run, with no case yet.
    fn suite(&self, case_count: u64) -> TestSuite {
        let facts = &self.running.facts;
        TestSuite {
            schema_version: SchemaVersion,
            row: SuiteRow {
                id: facts.id.clone(),
                started: facts.started.clone(),
                finished: Some(clock::timestamp(SystemTime::now())),
                repository: facts.repository.clone(),
                directory: facts.directory.clone(),
                tool_version: super::own_version(),
                llmlint_version: self.llmlint_version.clone(),
                harness_labels: harness_labels(),
                case_count,
                passed_count: 0,
                discovered_by: DiscoveredBy::Local,
            },
            cases: Vec::new(),
        }
    }

    fn url(&self, commit: &CommitId) -> Option<crate::documents::Url> {
        links::commit(self.repository.as_ref()?, commit)
    }

    fn case_run(&self, ran: &Ran, left: Option<&Linted>, rules: &[RuleRef]) -> CaseRun {
        let (case, report) = (ran.case, ran.report);
        let (status, reason) = match &report.ending {
            Ending::Ready => ("ready", None),
            Ending::Passed => ("passed", None),
            Ending::Failed => ("failed", None),
            Ending::Refused { refusal } => ("refused", Some(refusal.message.clone())),
            Ending::Errored { error } => ("errored", Some(error.clone())),
        };
        let subject = ran.subject.clone();
        CaseRun {
            name: case.name.clone(),
            subject: subject.or_else(|| case.subject.as_ref().map(|s| s.to_string())),
            commit: case.commit.clone(),
            base: case.base.clone(),
            pull_request: case.pull_request,
            url: self.url(&case.commit),
            status: CaseStatus::try_from(status.to_string()).expect("each word above is a status"),
            reason,
            passed: (report.ending == Ending::Passed).into(),
            seconds: report.timings.total,
            lint_run: left.map(|left| left.run.clone()),
            conversations: left
                .into_iter()
                .flat_map(|left| left.told.conversations.iter().zip(0..))
                .map(|(conversation, index)| CaseConversation {
                    index,
                    rules: conversation
                        .rules
                        .iter()
                        .filter_map(|id| named(rules, id.name()).id)
                        .collect(),
                    state: conversation.state,
                })
                .collect(),
            expectations: report
                .expectations
                .iter()
                .enumerate()
                .map(|(at, expectation)| self.expectation(expectation, at, left, rules))
                .collect(),
        }
    }

    fn expectation(
        &self,
        report: &ExpectationReport,
        at: usize,
        left: Option<&Linted>,
        rules: &[RuleRef],
    ) -> Expectation {
        let said = left.and_then(|left| {
            let mut outcomes = left.told.outcomes.iter();
            outcomes.find(|o| o.rule_id.name() == &*report.rule)
        });
        Expectation {
            rule: named(rules, &report.rule),
            expected: match &report.expected {
                Ask::Result(verdict) => Expected::Result(*verdict),
                Ask::Relevant(relevant) => Expected::Relevant((*relevant).into()),
                Ask::Rationale(text) => Expected::Rationale(text.clone()),
                Ask::At(asked) => Expected::At(self.expected_place(asked, report.place.as_ref())),
            },
            met: match report.outcome {
                Outcome::Met => Some(ExpectationResult::Met),
                Outcome::Unmet => Some(ExpectationResult::Unmet),
                Outcome::Unchecked => None,
            },
            actual: said.map(|said| said.outcome),
            rationale: said.and_then(|said| said.rationale.clone()),
            violations: said.map(|said| said.violations.clone()).unwrap_or_default(),
            reason: report.reason.clone(),
            cited: left
                .and_then(|left| left.cited.get(at).cloned())
                .unwrap_or_default(),
        }
    }

    /// Where `asked` points; with no text where the case ended before it was found.
    fn expected_place(&self, asked: &At, found: Option<&Place>) -> Place {
        match found {
            Some(place) => Place {
                text: self.kept_text(place.text.clone()),
                ..place.clone()
            },
            None => place(asked.file.clone(), asked.range, asked.side, String::new()),
        }
    }

    /// Add every rule outcome of `case`'s lint run.
    fn evaluate(
        &self,
        recorded: &mut Recorded,
        ran: &Ran,
        case: &CaseRun,
        told: &LintRun,
        rules: &[RuleRef],
    ) {
        for outcome in &told.outcomes {
            let rule = named(rules, outcome.rule_id.name());
            let number = recorded.rules.iter().position(|r| *r == rule);
            let number = number.unwrap_or_else(|| {
                recorded.rules.push(rule);
                recorded.rules.len() - 1
            });
            let judged = told.rule_set.as_ref();
            let judged = judged.and_then(|set| set.rules.iter().find(|r| r.id == outcome.rule_id));
            if let Some(judged) = judged {
                let known = recorded
                    .wordings
                    .iter()
                    .any(|(at, digest, _)| *at == number && *digest == judged.digest);
                if !known {
                    recorded.wordings.push((
                        number,
                        judged.digest.clone(),
                        judged.description.clone(),
                    ));
                }
            }
            let evaluation = TestEvaluation {
                suite: self.running.facts.id.clone(),
                case: case.name.clone(),
                timestamp: self.running.facts.started.clone(),
                repository: self.repository.clone(),
                commit: case.commit.clone(),
                url: case.url.clone(),
                files: ran.files.clone(),
                outcome: outcome.outcome,
                rationale: outcome.rationale.clone(),
                violations: outcome.violations.clone(),
                definition_digest: judged.map(|judged| judged.digest.clone()),
            };
            recorded.evaluations.push((number, evaluation));
        }
    }
}

/// Hold the repository of `row`, just recorded, to its limit, and finish whatever
/// removal was stopped before.
fn tidy(store: &Store, lint: &LintHistory, settings: &Settings, row: &SuiteRow) -> Result<()> {
    let own = match (&row.repository, &row.directory) {
        (Some(repository), _) => Some(RepositorySelector::Hosted(repository.clone())),
        (None, Some(directory)) => Some(RepositorySelector::Local(directory.clone())),
        (None, None) => None,
    };
    let suites = match (settings.history.max_suites, &own) {
        (Some(limit), Some(_)) => PruneSuites::Keep(limit.get()),
        _ if store.has_unfinished_removal()? => PruneSuites::Suite(Vec::new()),
        _ => return Ok(()),
    };
    store
        .prune(
            &suites,
            own.as_ref(),
            Some(&row.id),
            lint,
            PruneMode::Applied,
        )
        .map(|_| ())
}

/// The lines `range` covers of the file at `path` in the tree at `root`.
fn lines_at(root: &Path, path: &RepoFile, range: Range) -> String {
    let resolved = |path: &Path| dunce::canonicalize(path).ok();
    // A link a commit holds may lead out of the tree, where nothing was judged.
    let file = resolved(&root.join(&**path))
        .filter(|file| resolved(root).is_some_and(|root| file.starts_with(root)));
    let Some(bytes) = file.and_then(|file| std::fs::read(file).ok()) else {
        return String::new();
    };
    let skipped = usize::try_from(range.first_line() - 1).unwrap_or(usize::MAX);
    let count = usize::try_from(range.last_line() - range.first_line()).unwrap_or(usize::MAX);
    let text = String::from_utf8_lossy(&bytes);
    let lines: Vec<&str> = text
        .lines()
        .skip(skipped)
        .take(count.saturating_add(1))
        .collect();
    lines.join("\n")
}

fn place(path: RepoFile, range: Range, side: Side, text: String) -> Place {
    let columns = range.columns();
    Place {
        path,
        start: Position {
            line: range.first_line(),
            column: columns.map(|(first, _)| first),
        },
        end: Position {
            line: range.last_line(),
            column: columns.map(|(_, last)| last),
        },
        side,
        text,
    }
}

/// Give every file and line of `rule` its page, where one can be built.
fn link(rule: &mut CheckoutRule) {
    rule.source.url = links::file(&rule.source, None).or(rule.source.url.take());
    let line = |source, line: Option<u64>| line.and_then(|line| links::file(source, Some(line)));
    rule.url = line(&rule.source, rule.line).or(rule.url.take());
    for change in &mut rule.overrides {
        change.source.url = links::file(&change.source, None).or(change.source.url.take());
        change.url = line(&change.source, change.line).or(change.url.take());
    }
}

fn rule_ref(rule: &CheckoutRule) -> RuleRef {
    RuleRef {
        id: Some(rule.id.clone()),
        name: rule.name.clone(),
        source: Some(rule.source.clone()),
        url: rule.url.clone(),
    }
}

/// The rule of the real checkout called `name`, or one no config there declares.
fn named(rules: &[RuleRef], name: &str) -> RuleRef {
    let known = rules.iter().find(|rule| &*rule.name == name).cloned();
    known.unwrap_or_else(|| RuleRef {
        id: None,
        name: RuleName::try_from(name).expect("a rule id ends in a rule's name"),
        source: None,
        url: None,
    })
}

/// The labels oneharness's own history holds for this run. They are oneharness's to
/// check, so one it would refuse is passed over.
fn harness_labels() -> BTreeMap<LabelKey, LabelValue> {
    std::env::var("ONEHARNESS_HISTORY_LABELS")
        .unwrap_or_default()
        .split(',')
        .filter_map(|entry| entry.trim().split_once('='))
        .filter_map(|(key, value)| {
            Some((
                LabelKey::try_from(key.trim().to_string()).ok()?,
                LabelValue::try_from(value.trim().to_string()).ok()?,
            ))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::documents::RuleId;

    /// llmlint drops a place outside the files it judged, and judges no link that
    /// leads out of its tree, so no journey reaches this: it holds whatever llmlint
    /// comes to pass on.
    #[test]
    fn lines_are_read_inside_the_judged_tree_alone() {
        let root = tempfile::tempdir().unwrap();
        let tree = root.path().join("tree");
        std::fs::create_dir(&tree).unwrap();
        std::fs::write(tree.join("a.rs"), "one\ntwo\nthree\n").unwrap();
        std::fs::write(root.path().join("outside"), "private\n").unwrap();
        let read = |path: &str, range: &str| {
            let (path, range) = (path.try_into().unwrap(), range.try_into().unwrap());
            lines_at(&tree, &path, range)
        };
        assert_eq!(read("a.rs", "2-3"), "two\nthree");
        assert_eq!(read("a.rs", "9"), "");
        assert_eq!(read("gone.rs", "1"), "");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(root.path().join("outside"), tree.join("link")).unwrap();
            assert_eq!(read("link", "1"), "");
        }
    }

    #[test]
    fn every_name_a_rule_id_ends_in_is_a_rules_name() {
        for name in ["a", "Z9_", "no_unwrap"] {
            let id = RuleId::try_from(format!("local:/srv/llmlint.yml#{name}")).unwrap();
            assert_eq!(&*named(&[], id.name()).name, name);
        }
    }
}

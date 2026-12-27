//! What llmlint-test keeps of its suite runs, and the questions it answers about
//! them: the library behind `llmlint-test history`.
//!
//! Open a [`History`] and ask it. Each question has one method, which gives the
//! document of [`crate::documents`] the command of that name prints:
//!
//! ```no_run
//! use llmlint_test::history::{query::CasesQuery, History};
//!
//! let history = History::open(&["history.dir=/srv/example/history".into()])?;
//! for case in history.cases(&CasesQuery::default())?.rows {
//!     println!("{} {}", &*case.name, case.status.as_str());
//! }
//! # Ok::<(), llmlint_test::Error>(())
//! ```
//!
//! llmlint-test's own record answers everything but a lint run, its diff and its
//! conversations: those are llmlint's, kept in a history directory of its own that
//! only llmlint reads. Every list reads through the internal `origin::Origin` seam,
//! which knows nothing of files.

mod answer;
mod clock;
pub(crate) mod lint_runs;
mod origin;
mod private_files;
pub mod query;
pub(crate) mod recording;
mod store;
pub mod text;

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use self::lint_runs::LintHistory;
use self::origin::{LintAnswer, Origin, Recorded, Summary};
use self::query::{
    CaseOfSuite, CaseQuery, CasesQuery, ConversationQuery, EvaluationsQuery, PruneQuery, RunQuery,
    SuiteQuery, SuitesQuery, DEFAULT_DAYS,
};
pub(crate) use self::store::CheckoutRule;
use self::store::{Record, Started, Store};
use crate::documents::{
    Continuation, Directory, Discovery, DiscoveryName, DiscoveryState, LintPart, LintUnavailable,
    RepositoryTestUsage, RuleEvaluation, SchemaVersion, SuiteId, TestCase, TestCases,
    TestEvaluations, TestLint, TestPrune, TestSuite, TestSuites, TestUsage, Timestamp, ToolVersion,
    Wording,
};
use crate::error::{Error, IoAction, Result};
use crate::names::CaseName;
use crate::settings::{self, Settings};

/// The name this machine's own history has among its parts.
const LOCAL: &str = "local";

/// This llmlint-test's version.
fn own_version() -> ToolVersion {
    ToolVersion::try_from(crate::VERSION.to_string()).expect("a package's version is one")
}

/// The directory `settings` keep suite runs in, a relative one being under `cwd`.
pub(crate) fn directory(settings: &Settings, cwd: &Path) -> Result<PathBuf> {
    if let Some(written) = &settings.history.dir {
        return Ok(settings::placed(written, cwd));
    }
    default_directory().ok_or_else(|| Error::Setting {
        setting: "history.dir".to_string(),
        reason: "no home or data directory could be determined to keep suite runs in; set it"
            .to_string(),
    })
}

/// `llmlint-test/history` in the user's data directory, beside llmlint's own.
fn default_directory() -> Option<PathBuf> {
    let absolute = |name: &str| {
        let path = PathBuf::from(std::env::var_os(name)?);
        path.is_absolute().then_some(path)
    };
    let data = match absolute("XDG_DATA_HOME") {
        Some(data) => data.join("llmlint-test"),
        None if cfg!(windows) => absolute("LOCALAPPDATA")?.join("llmlint-test").join("data"),
        None => std::env::home_dir()?
            .join(".local")
            .join("share")
            .join("llmlint-test"),
    };
    Some(data.join("history"))
}

/// The suite runs kept on this machine.
pub struct History {
    store: Store,
    settings: Settings,
}

impl History {
    /// The history a question reads by the settings of `set` (each `path=value`), the
    /// environment and the user-level file. It covers every repository, so a
    /// project's own settings file is never read for it.
    pub fn open(set: &[String]) -> Result<History> {
        crate::check_environment()?;
        let user_level = settings::user_level_file();
        let files: Vec<&Path> = user_level.as_deref().into_iter().collect();
        let settings = settings::resolve(&files, &|name| std::env::var(name).ok(), set)?;
        let cwd = std::env::current_dir().map_err(|e| Error::io(IoAction::Resolve, ".", e))?;
        Ok(History {
            store: Store::open(directory(&settings, &cwd)?)?,
            settings,
        })
    }

    /// Keep a suite run that was run elsewhere: `evaluations` holds every rule judged
    /// in it, and `wordings` the text behind each `definition_digest` there. Its lint
    /// runs are llmlint's to keep, in `lint/` under the history directory.
    pub fn record(
        &self,
        suite: &TestSuite,
        evaluations: &[RuleEvaluation],
        wordings: &[Wording],
    ) -> Result<()> {
        let row = &suite.row;
        let recorded = Recorded::of(suite, evaluations, wordings);
        let recorded = recorded.held_to(&row.id).ok_or_else(|| {
            Error::Usage(format!(
                "suite run {:?} does not agree with itself: its counts must be of its own cases, \
                 and each evaluation of one of them, once, with its wording",
                row.id.as_str()
            ))
        })?;
        let running = self.store.begin_as(Started {
            id: row.id.clone(),
            started: row.started.clone(),
            repository: row.repository.clone(),
            directory: row.directory.clone(),
        })?;
        self.store.finish(
            running,
            &Record {
                recorded,
                checkout: Vec::new(),
                sessions: Default::default(),
                lint_bytes: 0,
            },
        )
    }

    /// The history directory.
    pub fn directory(&self) -> &Path {
        self.store.directory()
    }

    fn lint(&self) -> LintHistory {
        LintHistory::new(self.store.lint_directory(), self.settings.clone())
    }

    fn since(&self) -> Timestamp {
        clock::days_before(SystemTime::now(), DEFAULT_DAYS)
    }

    /// The suite runs, newest first unless `query` says otherwise.
    pub fn suites(&self, query: &SuitesQuery) -> Result<TestSuites> {
        answer::suites(self, query, &self.since())
    }

    /// One suite run, with every case it ran.
    pub fn suite(&self, id: &SuiteId) -> Result<TestSuite> {
        answer::suite(self, id)
    }

    /// Every case, those whose newest run was not as expected first unless `query`
    /// says otherwise.
    pub fn cases(&self, query: &CasesQuery) -> Result<TestCases> {
        answer::cases(self, query)
    }

    /// One case and its runs.
    pub fn case(&self, query: &CaseQuery) -> Result<TestCase> {
        answer::case(self, query, &self.since())
    }

    /// Every time a test judged one rule.
    pub fn evaluations(&self, query: &EvaluationsQuery) -> Result<TestEvaluations> {
        answer::evaluations(self, query, &self.since())
    }

    /// The lint run behind a case, or the one a judge's oneharness session belongs
    /// to.
    pub fn run(&self, query: &RunQuery) -> Result<TestLint> {
        let of = match query {
            RunQuery::Case(of) => of.clone(),
            RunQuery::Session { session } => answer::case_of_session(self, session)?,
        };
        answer::lint(self, &of, LintPart::Run, None)
    }

    /// The change a case's lint run judged, with its text.
    pub fn diff(&self, of: &CaseOfSuite) -> Result<TestLint> {
        answer::lint(self, of, LintPart::Diff, None)
    }

    /// One whole transcript of a case's lint run.
    pub fn conversation(&self, query: &ConversationQuery) -> Result<TestLint> {
        answer::lint(self, &query.of, LintPart::Conversation, Some(query.index))
    }

    /// The same transcript as its harness writes it for a person; `None` where
    /// [`History::conversation`] says why there is none.
    pub fn conversation_text(&self, query: &ConversationQuery) -> Result<Option<String>> {
        let Some(record) = self.store.record(&query.of.suite)? else {
            return Ok(None);
        };
        let mut cases = record.recorded.suite.cases.iter();
        match cases.find(|case| case.name == query.of.case) {
            Some(case) => self.lint().transcript(&record, case, query.index),
            None => Ok(None),
        }
    }

    /// How much disk suite runs take, and whose they are.
    pub fn usage(&self) -> Result<TestUsage> {
        let sizes = self.store.sizes()?;
        let mut repositories: Vec<RepositoryTestUsage> = sizes
            .repositories
            .into_iter()
            .map(|(repository, (suites, bytes))| RepositoryTestUsage {
                repository,
                suites,
                bytes,
            })
            .collect();
        repositories.sort_by(|a, b| (b.bytes, &a.repository).cmp(&(a.bytes, &b.repository)));
        let directory = self.directory();
        let absolute = std::path::absolute(directory)
            .map_err(|e| Error::io(IoAction::Resolve, directory, e))?;
        Ok(TestUsage {
            schema_version: SchemaVersion,
            directory: Directory::try_from(absolute.display().to_string()).map_err(Error::Usage)?,
            bytes: sizes.total,
            suites: sizes.suites,
            lint_bytes: sizes.lint,
            oldest: sizes.oldest,
            newest: sizes.newest,
            repositories,
            discovered: Vec::new(),
        })
    }

    /// Remove suite runs and their lint runs, or say what that would remove.
    pub fn prune(&self, query: &PruneQuery) -> Result<TestPrune> {
        let (suites, removed) = self.store.prune(
            &query.suites,
            query.repository.as_ref(),
            None,
            &self.lint(),
            query.yes,
        )?;
        Ok(TestPrune {
            schema_version: SchemaVersion,
            suites,
            runs: removed.runs,
            bytes: removed.bytes,
            applied: query.yes,
        })
    }
}

impl Origin for History {
    fn discovery(&self) -> Vec<Discovery> {
        vec![Discovery {
            name: DiscoveryName::try_from(LOCAL.to_string()).expect("the name is a constant"),
            state: DiscoveryState::Ok,
            reason: None,
            retry_after_seconds: None,
            missing_env: Vec::new(),
            // Read where it is, never reached for.
            last_reached: None,
            more: Continuation::Complete,
        }]
    }

    fn summaries(&self) -> Result<Vec<Summary>> {
        self.store.summaries()
    }

    fn suite(&self, id: &SuiteId) -> Result<Option<Recorded>> {
        Ok(self.store.record(id)?.map(|record| record.recorded))
    }

    fn lint(
        &self,
        suite: &SuiteId,
        case: &CaseName,
        what: LintPart,
        index: Option<u32>,
    ) -> Result<LintAnswer> {
        let missing = LintAnswer::Unavailable(LintUnavailable::Missing, None);
        let Some(record) = self.store.record(suite)? else {
            return Ok(missing);
        };
        let mut cases = record.recorded.suite.cases.iter();
        match cases.find(|run| run.name == *case) {
            Some(run) => History::lint(self).document(&record, run, what, index),
            None => Ok(missing),
        }
    }
}

/// `history <question>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryRequest {
    /// Setting assignments, `path=value`, applied in order over every other layer
    /// (the CLI's `--set`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub set: Vec<String>,
    /// The question.
    #[serde(flatten)]
    pub question: HistoryQuestion,
}

/// A question about past suite runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "question", rename_all = "lowercase")]
pub enum HistoryQuestion {
    /// [`History::suites`].
    Suites(SuitesQuery),
    /// [`History::suite`].
    Suite(SuiteQuery),
    /// [`History::cases`].
    Cases(CasesQuery),
    /// [`History::case`].
    Case(CaseQuery),
    /// [`History::evaluations`].
    Evaluations(EvaluationsQuery),
    /// [`History::run`].
    Run(RunQuery),
    /// [`History::diff`].
    Diff(CaseOfSuite),
    /// [`History::conversation`].
    Conversation(ConversationQuery),
    /// [`History::usage`].
    Usage,
    /// [`History::prune`].
    Prune(PruneQuery),
}

/// The document that answers a question.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(untagged)]
pub enum HistoryAnswer {
    /// `test-suites`.
    Suites(TestSuites),
    /// `test-suite`.
    Suite(TestSuite),
    /// `test-cases`.
    Cases(TestCases),
    /// `test-case`.
    Case(TestCase),
    /// `test-evaluations`.
    Evaluations(TestEvaluations),
    /// `test-lint`.
    Lint(TestLint),
    /// `test-usage`.
    Usage(TestUsage),
    /// `test-prune`.
    Prune(TestPrune),
}

impl HistoryRequest {
    /// Ask the question.
    pub fn ask(&self) -> Result<HistoryAnswer> {
        let history = History::open(&self.set)?;
        Ok(match &self.question {
            HistoryQuestion::Suites(query) => HistoryAnswer::Suites(history.suites(query)?),
            HistoryQuestion::Suite(query) => HistoryAnswer::Suite(history.suite(&query.id)?),
            HistoryQuestion::Cases(query) => HistoryAnswer::Cases(history.cases(query)?),
            HistoryQuestion::Case(query) => HistoryAnswer::Case(history.case(query)?),
            HistoryQuestion::Evaluations(query) => {
                HistoryAnswer::Evaluations(history.evaluations(query)?)
            }
            HistoryQuestion::Run(query) => HistoryAnswer::Lint(history.run(query)?),
            HistoryQuestion::Diff(of) => HistoryAnswer::Lint(history.diff(of)?),
            HistoryQuestion::Conversation(query) => {
                HistoryAnswer::Lint(history.conversation(query)?)
            }
            HistoryQuestion::Usage => HistoryAnswer::Usage(history.usage()?),
            HistoryQuestion::Prune(query) => HistoryAnswer::Prune(history.prune(query)?),
        })
    }
}

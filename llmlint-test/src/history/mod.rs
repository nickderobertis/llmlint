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
//!
//! It covers this machine's suite runs and what every discovery plugin of the setting
//! `history.discovery` gave when last refreshed. A question starts none of them but
//! for a lint run, a diff or a conversation of its own; [`History::refresh`] does.

mod answer;
mod clock;
mod discovered;
mod everywhere;
pub(crate) mod lint_runs;
mod origin;
mod private_files;
pub mod query;
pub(crate) mod recording;
mod registered;
mod store;
pub mod text;

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use llmlint::discovery::{Discovered, Sources};
pub use llmlint::discovery::{DiscoveryPlugin, Limits, PluginName};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use self::discovered::Found;
use self::everywhere::Everywhere;
use self::lint_runs::LintHistory;
use self::origin::{LintAnswer, Origin, Recorded, Summary};
use self::query::{
    CaseOfSuite, CaseQuery, CasesQuery, ConversationQuery, DiscoveredByQuery, EvaluationsQuery,
    PruneQuery, PruneSuites, RunQuery, SuiteQuery, SuitesQuery, DEFAULT_DAYS,
};
pub(crate) use self::store::CheckoutRule;
use self::store::{Record, Started, Store};
use crate::documents::{
    flag, Continuation, Directory, DiscoveredBy, DiscoveredUsage, Discovery, DiscoveryName,
    DiscoveryState, LintPart, LintUnavailable, RepositoryTestUsage, RuleEvaluation, SchemaVersion,
    SuiteId, TestCase, TestCases, TestEvaluations, TestLint, TestPrune, TestRefresh, TestSuite,
    TestSuites, TestUsage, Timestamp, ToolVersion, Wording,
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

/// Refuse a list of plugins no refresh could tell apart, or an entry that cannot be
/// one, in words that repeat nothing of an entry but its name.
pub(crate) fn check_plugins(plugins: &[DiscoveryPlugin]) -> std::result::Result<(), String> {
    // Opening the index touches no disk.
    Sources::<Found>::open(Path::new(""), plugins.to_vec())
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The suite runs kept on this machine, and what discovery plugins add to them.
pub struct History {
    local: Local,
    set: Vec<String>,
    /// The plugins the caller gave, above every settings layer.
    discovery: Option<Vec<DiscoveryPlugin>>,
    limits: Limits,
}

/// The suite runs kept on this machine.
struct Local {
    store: Store,
    settings: Settings,
}

/// The settings a question reads: `set`, the environment and the user-level file.
fn settings_of(set: &[String]) -> Result<Settings> {
    crate::check_environment()?;
    let user_level = settings::user_level_file();
    let files: Vec<&Path> = user_level.as_deref().into_iter().collect();
    settings::resolve(&files, &|name| std::env::var(name).ok(), set)
}

impl History {
    /// The history a question reads by the settings of `set` (each `path=value`), the
    /// environment and the user-level file. It covers every repository, so a
    /// project's own settings file is never read for it.
    pub fn open(set: &[String]) -> Result<History> {
        let settings = settings_of(set)?;
        let cwd = std::env::current_dir().map_err(|e| Error::io(IoAction::Resolve, ".", e))?;
        Ok(History {
            local: Local {
                store: Store::open(directory(&settings, &cwd)?)?,
                settings,
            },
            set: set.to_vec(),
            discovery: None,
            limits: Limits::default(),
        })
    }

    /// Answer over this machine's suite runs and `plugins`, in place of those
    /// `history.discovery` registers; none for this machine alone. What is indexed of
    /// a plugin left out stays.
    pub fn with_discovery(mut self, plugins: Vec<DiscoveryPlugin>) -> History {
        self.discovery = Some(plugins);
        self
    }

    /// Wait no longer than `limits` for a discovery plugin.
    pub fn with_discovery_limits(mut self, limits: Limits) -> History {
        self.limits = limits;
        self
    }

    /// The plugins in force, and the index of what they gave. The setting is read
    /// again for each question, so that one asked of a history long open keeps to the
    /// user-level file as it is by then. Where that file says which plugins there are,
    /// what is indexed of one it no longer registers is deleted first.
    fn sources_forgetting_taken_out(&self) -> Result<Sources<Found>> {
        // Beside `suites/` and `lint/`, and no part of this machine's own.
        let index = self.local.store.discovery_directory();
        let open = |plugins| -> Result<Sources<Found>> {
            Ok(Sources::open(&index, plugins)?.with_limits(self.limits))
        };
        if let Some(plugins) = &self.discovery {
            return open(plugins.clone());
        }
        let plugins = settings_of(&self.set)?.history.discovery;
        let by_user_level_file = plugins == settings::user_level_discovery()?;
        let sources = open(plugins)?;
        if by_user_level_file {
            registered::forget_taken_out(&index, &sources);
        }
        Ok(sources)
    }

    /// Where this machine's suite runs and each discovery plugin stood when last
    /// asked, in the order they are registered. Starts nothing.
    pub fn discovery(&self) -> Result<Vec<Discovery>> {
        let mut discovery = self.local.discovery();
        discovery.extend(self.sources_forgetting_taken_out()?.states());
        Ok(discovery)
    }

    /// The `schema_version` a discovery plugin last answered with, where that is why it
    /// is unavailable.
    pub fn answered_version(&self, plugin: &PluginName) -> Result<Option<u64>> {
        Ok(self
            .sources_forgetting_taken_out()?
            .answered_version(plugin))
    }

    /// Ask every discovery plugin, or the one of `query`, for what is new since it was
    /// last asked. Takes as long as the slowest does, two minutes at most, and holds up
    /// no question asked meanwhile.
    pub fn refresh(&self, query: &DiscoveredByQuery) -> Result<TestRefresh> {
        let only = query.discovered_by.as_ref();
        let sources = self.sources_forgetting_taken_out()?;
        let mut discovery = Vec::new();
        if only.is_none_or(|only| *only == DiscoveredBy::Local) {
            discovery = self.local.discovery();
        }
        match only {
            None => discovery.extend(sources.refresh(None)),
            Some(DiscoveredBy::Local) => {}
            Some(DiscoveredBy::Plugin(name)) => {
                discovery.extend(sources.refresh(Some(registered_name(&sources, name)?)));
            }
        }
        Ok(TestRefresh {
            schema_version: SchemaVersion,
            discovery,
        })
    }

    /// The `--refresh` of every question: [`Self::refresh`], then this history to ask,
    /// as in `history.refreshed(&DiscoveredByQuery::default())?.suites(&query)`.
    pub fn refreshed(&self, query: &DiscoveredByQuery) -> Result<&History> {
        self.refresh(query)?;
        Ok(self)
    }

    /// Give `ask` all of it, or the part that came through `only`.
    fn over<T>(
        &self,
        only: Option<&DiscoveredBy>,
        ask: impl FnOnce(&Everywhere) -> Result<T>,
    ) -> Result<T> {
        let sources = self.sources_forgetting_taken_out()?;
        if let Some(DiscoveredBy::Plugin(name)) = only {
            registered_name(&sources, name)?;
        }
        ask(&Everywhere::of(&self.local, &sources, only.cloned())?)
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
        let running = self.local.store.begin_as(Started {
            id: row.id.clone(),
            started: row.started.clone(),
            repository: row.repository.clone(),
            directory: row.directory.clone(),
        })?;
        self.local.store.finish(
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
        self.local.store.directory()
    }

    fn since(&self) -> Timestamp {
        clock::days_before(SystemTime::now(), DEFAULT_DAYS)
    }

    /// The suite runs, newest first unless `query` says otherwise.
    pub fn suites(&self, query: &SuitesQuery) -> Result<TestSuites> {
        self.over(query.only.discovered_by.as_ref(), |origin| {
            answer::suites(origin, query, &self.since())
        })
    }

    /// One suite run, with every case it ran.
    pub fn suite(&self, id: &SuiteId) -> Result<TestSuite> {
        self.over(None, |origin| answer::suite(origin, id))
    }

    /// Every case, those whose newest run was not as expected first unless `query`
    /// says otherwise.
    pub fn cases(&self, query: &CasesQuery) -> Result<TestCases> {
        self.over(query.only.discovered_by.as_ref(), |origin| {
            answer::cases(origin, query)
        })
    }

    /// One case and its runs.
    pub fn case(&self, query: &CaseQuery) -> Result<TestCase> {
        self.over(query.only.discovered_by.as_ref(), |origin| {
            answer::case(origin, query, &self.since())
        })
    }

    /// Every time a test judged one rule.
    pub fn evaluations(&self, query: &EvaluationsQuery) -> Result<TestEvaluations> {
        self.over(query.only.discovered_by.as_ref(), |origin| {
            answer::evaluations(origin, query, &self.since())
        })
    }

    /// The lint run behind a case, or the one a judge's oneharness session belongs
    /// to. That of a discovery plugin's suite run comes from its program, here and in
    /// the two below.
    pub fn run(&self, query: &RunQuery) -> Result<TestLint> {
        self.over(None, |origin| {
            let of = match query {
                RunQuery::Case(of) => of.clone(),
                RunQuery::Session { session } => answer::case_of_session(origin, session)?,
            };
            answer::lint(origin, &of, LintPart::Run, None)
        })
    }

    /// The change a case's lint run judged, with its text.
    pub fn diff(&self, of: &CaseOfSuite) -> Result<TestLint> {
        self.over(None, |origin| {
            answer::lint(origin, of, LintPart::Diff, None)
        })
    }

    /// One whole transcript of a case's lint run.
    pub fn conversation(&self, query: &ConversationQuery) -> Result<TestLint> {
        self.over(None, |origin| {
            answer::lint(origin, &query.of, LintPart::Conversation, Some(query.index))
        })
    }

    /// The same transcript for a person to read: as its harness writes it, or made of
    /// the records a discovery plugin gives. `None` where [`History::conversation`]
    /// says why there is none.
    pub fn conversation_text(&self, query: &ConversationQuery) -> Result<Option<String>> {
        // A damaged one is a plugin's to give, or an error of the question itself.
        match self.local.store.record(&query.of.suite).ok().flatten() {
            Some(record) => self.local.transcript(&record, query),
            None => Ok(discovered_text(&self.conversation(query)?)),
        }
    }

    /// Every discovery plugin of `discovery`, for a person to be told about.
    fn standing(&self, discovery: Vec<Discovery>) -> Result<Vec<text::Standing>> {
        let sources = self.sources_forgetting_taken_out()?;
        Ok(discovery
            .into_iter()
            .filter_map(|one| {
                let name = PluginName::try_from(one.name.as_str().to_string()).ok()?;
                let answered = sources.answered_version(&name);
                Some((one, answered))
            })
            .collect())
    }

    /// How much disk this machine's suite runs take, and whose they are; and apart from
    /// it what is indexed of each discovery plugin.
    pub fn usage(&self) -> Result<TestUsage> {
        let sizes = self.local.store.sizes()?;
        let discovered = self.sources_forgetting_taken_out()?.bytes().into_iter();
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
            discovered: discovered
                .map(|(name, bytes)| DiscoveredUsage {
                    name: name.into(),
                    bytes,
                })
                .collect(),
        })
    }

    /// Remove suite runs of this machine and their lint runs, or say what that would
    /// remove. Naming one that came through a discovery plugin is refused: those are
    /// only read.
    pub fn prune(&self, query: &PruneQuery) -> Result<TestPrune> {
        if let PruneSuites::Suite(ids) = &query.suites {
            self.refuse_to_remove_a_plugins(ids)?;
        }
        let (suites, removed) = self.local.store.prune(
            &query.suites,
            query.repository.as_ref(),
            None,
            &self.local.lint(),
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

    fn refuse_to_remove_a_plugins(&self, ids: &[SuiteId]) -> Result<()> {
        self.over(None, |origin| {
            for id in ids {
                let from = origin.plugin_of(id).filter(|_| !self.local.store.holds(id));
                if let Some(from) = from {
                    return Err(Error::Usage(format!(
                        "suite run {:?} came through discovery plugin {from}, which is read-only \
                         here; nothing was removed. A prune removes this machine's own suite runs",
                        id.as_str()
                    )));
                }
            }
            Ok(())
        })
    }
}

/// The plugin `asked` names, which must be registered.
fn registered_name<'a, D: Discovered>(
    sources: &'a Sources<D>,
    asked: &DiscoveryName,
) -> Result<&'a PluginName> {
    let names = || sources.plugins().iter().map(|plugin| &plugin.name);
    names()
        .find(|name| name.as_str() == asked.as_str())
        .ok_or_else(|| {
            let known: Vec<&str> = std::iter::once(LOCAL)
                .chain(names().map(PluginName::as_str))
                .collect();
            Error::Usage(format!(
                "no discovery plugin is registered as {:?}; suite runs are discovered by: {}",
                asked.as_str(),
                known.join(", ")
            ))
        })
}

/// The transcript in a discovery plugin's `document`.
fn discovered_text(document: &TestLint) -> Option<String> {
    let records = document.conversation.as_ref()?.0.get("records")?;
    records
        .as_array()
        .map(|records| everywhere::transcript(records))
}

impl Local {
    fn lint(&self) -> LintHistory {
        LintHistory::new(self.store.lint_directory(), self.settings.clone())
    }

    fn transcript(&self, record: &Record, query: &ConversationQuery) -> Result<Option<String>> {
        let mut cases = record.recorded.suite.cases.iter();
        match cases.find(|case| case.name == query.of.case) {
            Some(case) => self.lint().transcript(record, case, query.index),
            None => Ok(None),
        }
    }
}

impl Origin for Local {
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
            Some(run) => Local::lint(self).document(&record, run, what, index),
            None => Ok(missing),
        }
    }
}

flag!(
    /// Whether the discovery plugins are asked for what is new before an answer.
    RefreshMode,
    true: /// They are.
    First,
    false: /// The answer is from what they gave before.
    NotAsked
);

fn not_asked() -> RefreshMode {
    RefreshMode::NotAsked
}

fn is_not_asked(mode: &RefreshMode) -> bool {
    *mode == RefreshMode::NotAsked
}

/// `history <question>`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct HistoryRequest {
    /// Setting assignments, `path=value`, applied in order over every other layer
    /// (the CLI's `--set`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub set: Vec<String>,
    /// Ask the discovery plugins for what is new first: the one the question keeps to,
    /// or every one.
    #[serde(default = "not_asked", skip_serializing_if = "is_not_asked")]
    pub refresh: RefreshMode,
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
    /// [`History::refresh`].
    Refresh(DiscoveredByQuery),
}

impl HistoryQuestion {
    /// The one source the answer is narrowed to.
    fn discovered_by(&self) -> Option<&DiscoveredBy> {
        let only = match self {
            HistoryQuestion::Suites(query) => &query.only,
            HistoryQuestion::Cases(query) => &query.only,
            HistoryQuestion::Case(query) => &query.only,
            HistoryQuestion::Evaluations(query) => &query.only,
            HistoryQuestion::Refresh(query) => query,
            _ => return None,
        };
        only.discovered_by.as_ref()
    }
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
    /// `test-refresh`.
    Refresh(TestRefresh),
}

impl HistoryRequest {
    /// Ask the question.
    pub fn ask(&self) -> Result<HistoryAnswer> {
        let history = History::open(&self.set)?;
        // A refresh does it itself, and none is asked twice.
        let is_refresh = matches!(self.question, HistoryQuestion::Refresh(_));
        if self.refresh == RefreshMode::First && !is_refresh {
            history.refresh(&DiscoveredByQuery {
                discovered_by: self.question.discovered_by().cloned(),
            })?;
        }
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
            HistoryQuestion::Refresh(query) => HistoryAnswer::Refresh(history.refresh(query)?),
        })
    }

    /// `answer`, which [`Self::ask`] gave, for a person to read.
    pub fn text(&self, answer: &HistoryAnswer) -> Result<String> {
        let history = History::open(&self.set)?;
        let transcript = match (&self.question, answer) {
            (HistoryQuestion::Conversation(query), HistoryAnswer::Lint(document)) => {
                match history.local.store.record(&query.of.suite).ok().flatten() {
                    Some(record) => history.local.transcript(&record, query)?,
                    // At hand, so its program is not asked for it again.
                    None => discovered_text(document),
                }
            }
            _ => None,
        };
        let discovery = match answer {
            HistoryAnswer::Refresh(document) => document.discovery.clone(),
            _ => history.discovery()?,
        };
        let plugins = history.standing(discovery)?;
        Ok(text::human(answer, transcript.as_deref(), &plugins))
    }
}

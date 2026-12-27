//! The questions, each a method giving the document the command of that name prints.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use llmlint::discovery::DiscoveryPlugin;
use llmlint::history::documents::{
    HistoryConversation, HistoryDiff, HistoryList, HistoryOverview, HistoryPrune, HistoryRule,
    HistoryRules, HistoryRun, HistoryUsage, PruneMode, SessionId,
};
use llmlint::history::links::LinkResolver;
use llmlint::history::query::{
    Filters, Page, PruneQuery, RuleQuery, RulesQuery, RunSelector, RunsQuery,
};
use llmlint::history::{Answer, History};
use serde::Deserialize;

use crate::conversations::Sessions;
use crate::error::{ApiError, ErrorCode};
use crate::links::{Asking, Given, Installed, LinkMaker, LinkState, Links, Program};
use crate::query::{check, Removal};
use crate::refresh::Refresher;
use crate::suites::{
    Question, Suites, TestAvailability, TestDocument, TestProgram, TestQuery, TestRunRef,
};

type Asked<T> = Result<T, ApiError>;

/// What a judge's session belongs to.
#[derive(Debug, Clone, PartialEq)]
pub struct SessionRun {
    pub run: HistoryRun,
    /// Which of the run's conversations it is, from 0.
    pub conversation: u32,
    /// The case that made the run, where a test did.
    pub test: Option<TestRunRef>,
}

/// What llmlint keeps of its runs, and llmlint-test of its own, to be asked by a server.
/// A clone is the same API.
#[derive(Clone)]
pub struct LlmlintApi(Arc<Shared>);

struct Shared {
    directory: PathBuf,
    discovery: Option<Vec<DiscoveryPlugin>>,
    links: Arc<LinkMaker>,
    suites: Suites,
    removal: RemovalPolicy,
    refresher: Arc<Refresher>,
    test_refresher: Arc<Refresher>,
}

/// Makes an [`LlmlintApi`]. Whatever is not given is found as the command line finds it.
#[derive(Default)]
pub struct LlmlintApiBuilder {
    directory: Option<PathBuf>,
    discovery: Option<Vec<DiscoveryPlugin>>,
    onevcs: Option<PathBuf>,
    links: Option<Box<dyn Program>>,
    tests: TestProgram,
    removal: RemovalPolicy,
}

/// What the prune routes may do.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum RemovalPolicy {
    #[default]
    OnlyCounts,
    Removes,
}

impl LlmlintApiBuilder {
    /// The history directory: else `LLMLINT_HISTORY_DIR`, the user-level config's, and
    /// the platform's own place.
    pub fn directory(mut self, directory: PathBuf) -> Self {
        self.directory = Some(directory);
        self
    }

    /// The discovery plugins to ask, none for this machine alone: else those
    /// `LLMLINT_HISTORY_DISCOVERY` or the user-level config registers.
    pub fn discovery(mut self, plugins: Vec<DiscoveryPlugin>) -> Self {
        self.discovery = Some(plugins);
        self
    }

    /// The onevcs that makes links: else the one `LLMLINT_UI_ONEVCS` names, one beside
    /// this program, and the one on `PATH`.
    pub fn onevcs(mut self, program: PathBuf) -> Self {
        self.onevcs = Some(program);
        self
    }

    /// Make links with `resolver`, in place of any onevcs. It is asked off the caller's
    /// thread, and an answer goes out without what it takes long over.
    pub fn links(mut self, resolver: impl LinkResolver + Send + Sync + 'static) -> Self {
        self.links = Some(Box::new(Given(resolver)));
        self
    }

    /// Where llmlint-test is.
    pub fn tests(mut self, program: TestProgram) -> Self {
        self.tests = program;
        self
    }

    // llmlint: ignore-block[invalid_states_unrepresentable] this signature is a contract shared with the servers being written against it; it is read into `RemovalPolicy` at once
    /// Whether both prune routes may remove what they count. They may not unless told.
    pub fn removal(mut self, allowed: bool) -> Self {
        // llmlint: ignore-end[invalid_states_unrepresentable]
        self.removal = match allowed {
            true => RemovalPolicy::Removes,
            false => RemovalPolicy::OnlyCounts,
        };
        self
    }

    /// Fails where no history directory can be determined, or a plugin cannot be one.
    pub fn build(self) -> Asked<LlmlintApi> {
        // Every repository's history is one, so no repository's own config is read.
        let home = std::env::home_dir().unwrap_or_else(std::env::temp_dir);
        let directory = match self.directory {
            Some(directory) => directory,
            None => History::discover(&home, None)?.directory().to_path_buf(),
        };
        let given = self.onevcs;
        let program = self.links.unwrap_or(Box::new(Installed { given }));
        let api = LlmlintApi(Arc::new(Shared {
            directory,
            discovery: self.discovery,
            links: LinkMaker::new(program),
            suites: Suites::new(self.tests),
            removal: self.removal,
            refresher: Arc::default(),
            test_refresher: Arc::default(),
        }));
        api.0.history()?.discovery()?;
        Ok(api)
    }
}

impl Shared {
    /// The history as it is now, which starts nothing.
    fn history(&self) -> Asked<History> {
        let history = History::open(&self.directory)?.with_conversations(Sessions);
        Ok(match &self.discovery {
            Some(plugins) => history.with_discovery(plugins.clone()),
            None => history,
        })
    }

    /// What `ask` gives, with whatever links are there in time.
    fn linked<T>(&self, ask: impl FnOnce(&History) -> Asked<Answer<T>>) -> Asked<WithLinks<T>> {
        let state = Arc::new(Mutex::new(LinkState::Ready));
        let history = self.history()?.with_links(Asking {
            maker: Arc::clone(&self.links),
            state: Arc::clone(&state),
        });
        let document = ask(&history)?.document;
        let links = *state.lock().unwrap_or_else(PoisonError::into_inner);
        Ok(WithLinks { document, links })
    }

    /// Whether `removal` may be made.
    fn allows(&self, mode: PruneMode) -> Asked<()> {
        match (mode, self.removal) {
            (PruneMode::Applied, RemovalPolicy::OnlyCounts) => Err(ApiError::new(
                ErrorCode::RemovalRefused,
                "nothing may be removed here; ask without `apply` to count, and remove with the \
                 command line",
            )),
            _ => Ok(()),
        }
    }
}

/// A document, and how its links stood when it went out.
pub(crate) struct WithLinks<T> {
    pub document: T,
    pub links: LinkState,
}

impl LlmlintApi {
    pub fn builder() -> LlmlintApiBuilder {
        LlmlintApiBuilder::default()
    }

    /// The routes, relative to wherever they are nested.
    pub fn router(&self) -> axum::Router {
        crate::routes::router(self.clone())
    }

    /// The directory llmlint's history is read from.
    pub fn directory(&self) -> &std::path::Path {
        &self.0.directory
    }

    /// Give `ask` a thread of its own, since every question reads files or waits for a
    /// program.
    async fn aside<T: Send + 'static>(
        &self,
        ask: impl FnOnce(&Shared) -> Asked<T> + Send + 'static,
    ) -> Asked<T> {
        let shared = Arc::clone(&self.0);
        let asked = tokio::task::spawn_blocking(move || ask(&shared)).await;
        asked.unwrap_or_else(|_| {
            Err(ApiError::new(
                ErrorCode::Failed,
                "the question ended before it was answered",
            ))
        })
    }

    /// A question about llmlint's history, whose plugins are asked behind the answer.
    async fn question<T: Send + 'static>(
        &self,
        ask: impl FnOnce(&Shared) -> Asked<T> + Send + 'static,
    ) -> Asked<T> {
        let answer = self.aside(ask).await;
        let shared = Arc::clone(&self.0);
        self.0.refresher.nudge(move || {
            // Whatever is wrong with a plugin is in the next answer.
            if let Ok(history) = shared.history() {
                let _ = history.refresh(None);
            }
        });
        answer
    }

    /// Every repository, and what its runs add up to.
    pub async fn overview(&self, filters: Filters) -> Asked<HistoryOverview> {
        self.question(move |shared| Ok(shared.history()?.overview(&filters)?))
            .await
    }

    /// A page of runs.
    pub async fn runs(&self, query: RunsQuery) -> Asked<HistoryList> {
        Ok(self.linked_runs(query).await?.document)
    }

    pub(crate) async fn linked_runs(&self, query: RunsQuery) -> Asked<WithLinks<HistoryList>> {
        check(&query.page)?;
        self.question(move |shared| shared.linked(|history| Ok(history.runs(&query)?)))
            .await
    }

    /// One run whole.
    pub async fn run(&self, id: RunSelector) -> Asked<HistoryRun> {
        Ok(self.linked_run(id).await?.document)
    }

    pub(crate) async fn linked_run(&self, id: RunSelector) -> Asked<WithLinks<HistoryRun>> {
        self.question(move |shared| shared.linked(|history| Ok(history.run(&id)?)))
            .await
    }

    /// The change one run judged, with its text.
    pub async fn diff(&self, run: RunSelector) -> Asked<HistoryDiff> {
        Ok(self.linked_diff(run).await?.document)
    }

    pub(crate) async fn linked_diff(&self, run: RunSelector) -> Asked<WithLinks<HistoryDiff>> {
        self.question(move |shared| shared.linked(|history| Ok(history.diff(&run)?)))
            .await
    }

    /// A page of rules, with how each has fared.
    pub async fn rules(&self, query: RulesQuery) -> Asked<HistoryRules> {
        Ok(self.linked_rules(query).await?.document)
    }

    pub(crate) async fn linked_rules(&self, query: RulesQuery) -> Asked<WithLinks<HistoryRules>> {
        check(&query.page)?;
        self.question(move |shared| shared.linked(|history| Ok(history.rules(&query)?)))
            .await
    }

    /// One rule's history.
    pub async fn rule(&self, query: RuleQuery) -> Asked<HistoryRule> {
        Ok(self.linked_rule(query).await?.document)
    }

    pub(crate) async fn linked_rule(&self, query: RuleQuery) -> Asked<WithLinks<HistoryRule>> {
        check(&query.page)?;
        self.question(move |shared| shared.linked(|history| Ok(history.rule(&query)?)))
            .await
    }

    /// The disk this machine's history takes.
    pub async fn usage(&self) -> Asked<HistoryUsage> {
        self.question(|shared| Ok(shared.history()?.usage()?)).await
    }

    /// The transcript behind a verdict: conversation `index` of a run.
    pub async fn conversation(&self, run: RunSelector, index: u32) -> Asked<HistoryConversation> {
        self.question(move |shared| Ok(shared.history()?.conversation(&run, index)?))
            .await
    }

    /// Count this machine's runs, or remove them where the API was built to.
    pub async fn prune(&self, query: PruneQuery) -> Asked<HistoryPrune> {
        self.aside(move |shared| {
            shared.allows(query.mode)?;
            Ok(shared.history()?.prune(&query)?)
        })
        .await
    }

    /// Whether links can be made, and which onevcs is needed where not.
    pub async fn links(&self) -> Asked<Links> {
        self.aside(|shared| Ok(shared.links.standing())).await
    }

    /// The run a judge's oneharness session belongs to: llmlint's own, else a test's lint
    /// run; `None` where neither has one.
    pub async fn session(&self, session: &str) -> Asked<Option<SessionRun>> {
        let Ok(asked) = SessionId::try_from(session.to_string()) else {
            return Ok(None);
        };
        self.aside(move |shared| {
            if let Some(found) = shared.own_session(&asked)? {
                return Ok(Some(found));
            }
            if !shared.suites.is_installed() {
                return Ok(None);
            }
            let question = Question::Session(asked.clone());
            let answer = match shared.suites.ask(&question) {
                Err(error) if error.code == ErrorCode::NotFound => return Ok(None),
                answer => answer?,
            };
            #[derive(Deserialize)]
            struct TestLint {
                #[serde(flatten)]
                test: TestRunRef,
                run: Option<HistoryRun>,
            }
            let TestLint { test, run } = answer.read()?;
            Ok(run.and_then(|run| SessionRun::of(run, &asked, Some(test))))
        })
        .await
    }

    /// Whether llmlint-test can be asked.
    pub async fn tests(&self) -> Asked<TestAvailability> {
        self.aside(|shared| shared.suites.availability()).await
    }

    pub(crate) fn has_tests(&self) -> bool {
        self.0.suites.is_installed()
    }

    pub(crate) async fn ask_tests(&self, question: Question) -> Asked<TestDocument> {
        let answer = self.aside(move |shared| shared.suites.ask(&question)).await;
        if self.0.suites.is_installed() {
            let shared = Arc::clone(&self.0);
            self.0.test_refresher.nudge(move || shared.suites.refresh());
        }
        answer
    }

    /// A page of suite runs.
    pub async fn test_suites(&self, query: TestQuery) -> Asked<TestDocument> {
        self.ask_tests(Question::Suites(query)).await
    }

    /// One suite run, with every case it ran.
    pub async fn test_suite(&self, id: &str) -> Asked<TestDocument> {
        self.ask_tests(Question::Suite(id.to_string())).await
    }

    /// A page of cases.
    pub async fn test_cases(&self, query: TestQuery) -> Asked<TestDocument> {
        self.ask_tests(Question::Cases(query)).await
    }

    /// One case and its runs.
    pub async fn test_case(&self, name: &str, query: TestQuery) -> Asked<TestDocument> {
        self.ask_tests(Question::Case(name.to_string(), query))
            .await
    }

    /// Every time a test judged the one rule of `query`.
    pub async fn test_evaluations(&self, query: TestQuery) -> Asked<TestDocument> {
        self.ask_tests(Question::Evaluations(query)).await
    }

    /// The lint run behind a case.
    pub async fn test_run(&self, of: TestRunRef) -> Asked<TestDocument> {
        self.ask_tests(Question::Run(of)).await
    }

    /// The change that lint run judged.
    pub async fn test_diff(&self, of: TestRunRef) -> Asked<TestDocument> {
        self.ask_tests(Question::Diff(of)).await
    }

    /// Conversation `index` of that lint run.
    pub async fn test_conversation(&self, of: TestRunRef, index: u32) -> Asked<TestDocument> {
        self.ask_tests(Question::Conversation(of, index)).await
    }

    /// The disk this machine's suite runs take.
    pub async fn test_usage(&self) -> Asked<TestDocument> {
        self.ask_tests(Question::Usage).await
    }

    /// Count this machine's suite runs, or remove them where the API was built to.
    pub async fn test_prune(&self, removal: Removal) -> Asked<TestDocument> {
        self.0.allows(removal.mode)?;
        self.ask_tests(Question::Prune(removal)).await
    }
}

impl Shared {
    /// The run of llmlint's own that `session` judged in, however long ago.
    fn own_session(&self, session: &SessionId) -> Asked<Option<SessionRun>> {
        let history = self.history()?.with_links(llmlint::history::links::NoLinks);
        let query = RunsQuery {
            filters: Filters {
                session: Some(session.clone()),
                since: "1970-01-01".parse().ok(),
                ..Filters::default()
            },
            page: Page {
                cursor: None,
                limit: std::num::NonZeroUsize::new(1),
            },
            ..RunsQuery::default()
        };
        let Some(row) = history.runs(&query)?.document.rows.into_iter().next() else {
            return Ok(None);
        };
        let run = self.linked(|history| Ok(history.run(&row.id.into())?))?;
        Ok(SessionRun::of(run.document, session, None))
    }
}

impl SessionRun {
    fn of(run: HistoryRun, session: &SessionId, test: Option<TestRunRef>) -> Option<Self> {
        let asked = session.as_str();
        let conversation = run.conversations.iter().position(|one| {
            one.session.as_ref().is_some_and(|name| name == session)
                || one.history_ids.iter().any(|id| id.as_str() == asked)
        })?;
        Some(SessionRun {
            run,
            conversation: conversation as u32,
            test,
        })
    }
}
